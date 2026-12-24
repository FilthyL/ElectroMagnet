#!/usr/bin/env python3
"""Uses the real app on an emulated phone and checks that it keeps downloading
however the phone tries to stop it.

  test.py app.apk              downloads a free film from the Internet Archive
  test.py app.apk x.torrent    uses this torrent; someone must connect to port 14240

If there is a before.apk beside app.apk, that version is updated to this one.

The emulator has to allow "adb root", which images without Google Play do.
"""
import base64
import http.cookiejar
import json
import os
import re
import struct
import subprocess
import sys
import time
import urllib.error
import urllib.request

APP = 'app.electromagnet'
DATA = f'/data/user/0/{APP}/no_backup/data'
ADB = os.path.join(os.environ.get('ANDROID_HOME', ''), 'platform-tools/adb')
SLOW = float(os.environ.get('SLOW', 1))  # for emulators without hardware help
LIMIT = 150_000  # bytes a second, so there is time to test
web = None
PICKED = {}


def adb(*args, ok=True, time_limit=120):
    done = subprocess.run([ADB, *args], capture_output=True, text=True, timeout=time_limit * SLOW)
    if ok and done.returncode:
        raise SystemExit(f'adb {args}: {done.stdout}{done.stderr}')
    return done.stdout.strip()


def shell(command, **more):
    if command.startswith('input '):
        # A busy emulator sometimes refuses to touch the screen at all.
        for _ in range(3):
            done = subprocess.run([ADB, 'shell', command], capture_output=True, text=True, timeout=120 * SLOW)
            if not done.returncode:
                return done.stdout.strip()
            still_there(command)
            print(f'    the phone refused: {command} {done.stderr.strip()}')
            time.sleep(5)
    return adb('shell', command, **more)


def wait(what, look, seconds=60):
    end = time.time() + seconds * SLOW
    while time.time() < end:
        try:
            found = look()
        except (OSError, ValueError, subprocess.TimeoutExpired):
            found = None
        if found:
            return found
        time.sleep(1)
        still_there(what)
    fail(what)


def still_there(what):
    """Nothing else can be found out from a phone that is gone, so that is said at once. It is a failure."""
    for _ in range(3):
        try:
            if subprocess.run([ADB, 'get-state'], capture_output=True, text=True, timeout=30 * SLOW).stdout.strip() == 'device':
                return
        except subprocess.TimeoutExpired:
            pass
        time.sleep(10)
    raise SystemExit(f'FAILED: the phone is gone, while waiting for: {what}')


# How a process of the app may not end: an exit code of its own, a crash (also in the engine), standing still, or not starting.
BAD_ENDS = {'1': 'ended itself', '4': 'crashed', '5': 'crashed in the engine', '6': 'stood still', '7': 'did not start'}


def ends():
    """How the app's processes ended so far, by Android's own records. Android 10 doesn't keep any."""
    records = shell(f'dumpsys activity exit-info {APP}', ok=False)
    return re.findall(r'timestamp=(\S+ \S+) pid=(\d+).*?process=(\S+) reason=(\d+) \(([^)]*)\).*?status=(\d+)', records, re.S)


def crashes():
    """What the log says about crashes of the app, or of the web viewer that shows its page."""
    ours = rf'Process: {APP}|>>> ({APP}|\S*webview\S*) <<<|am_(crash|anr).*{APP}|the web viewer is gone, crashed: true'
    logs = shell('logcat -d -b crash; logcat -d -b events | grep -E "am_crash|am_anr"; logcat -d -s page:W', ok=False)
    return [line for line in logs.splitlines() if re.search(ours, line)]


def fail(what):
    still_there(what)
    print(shell('logcat -d -t 2000 | grep -iE "electromagnet|chromium|FATAL|AndroidRuntime" | tail -40', ok=False))
    print('--- crashes in the log\n', shell('logcat -d -b crash | tail -60', ok=False))
    print('--- how the app ended before\n', shell(f'dumpsys activity exit-info {APP}', ok=False)[:6000])
    print(shell('uptime; top -b -n 1 -m 8 | tail -9; dumpsys activity activities | grep -iE "resumedactivity"', ok=False))
    picture = subprocess.run([ADB, 'exec-out', 'screencap', '-p'], capture_output=True, timeout=60 * SLOW).stdout
    print('PICTURE', base64.b64encode(picture).decode())
    print('On the screen:', re.findall(r'(?:text|content-desc|resource-id)="([^"]+)"', screen()))
    raise SystemExit(f'FAILED: {what}')


running = None  # the app's process, until the test itself ends it


def will_end():
    """Said before the test ends the app itself."""
    global running
    healthy('before it is ended')
    running = None


def healthy(what, downloading=False):
    """No crash, and no quiet restart either. While nothing is downloading, Android may take the memory back."""
    global running
    now = process()
    # The web viewer's own process ends itself, without an error, when the app is ended.
    normal = lambda end: end[2] != APP and end[3] == '1' and end[5] == '0'
    bad = [end for end in ends() if end[3] in BAD_ENDS and not normal(end) or end[3] == '2' and end[5] != '9']
    if bad or crashes():
        print(bad, crashes())
        fail(f'{what}: the app or its web viewer crashed')
    needed_memory = any(end[1] == running and end[3] == '3' for end in ends()) and not downloading
    if running and now != running and not needed_memory:
        fail(f'{what}: the app ended and started again by itself ({running}, now {now})')
    running = now or None


def passed(what):
    print(f'ok  {what}', flush=True)


def connect():
    """Signs in to the engine with the key from the app's private storage."""
    global web
    shell('true')
    adb('forward', 'tcp:18787', 'tcp:8787')
    web = urllib.request.build_opener(urllib.request.ProxyHandler({}), urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
    api('login', {'secret': json.loads(shell(f'cat {DATA}/secret.json', ok=False))['token']})


def api(path, body=None, method=None, kind='application/json'):
    data = json.dumps(body).encode() if isinstance(body, dict) else body
    headers = {'X-Electromagnet': '1', 'Host': '127.0.0.1:8787', 'Origin': 'http://127.0.0.1:8787', 'Content-Type': kind}
    request = urllib.request.Request(f'http://127.0.0.1:18787/api/{path}', data, headers, method=method)
    try:
        with web.open(request, timeout=30 * SLOW) as reply:
            return json.loads(reply.read())
    except urllib.error.HTTPError as e:
        raise ValueError(f'{path}: {e.code} {e.read()[:300]}') from e


def engine():
    connect()
    if len(sys.argv) > 2:
        # Other people reach the app on a port that changes at every start.
        user = shell(f'stat -c %u /data/user/0/{APP}')
        rows = [line.split() for line in shell('cat /proc/net/tcp /proc/net/tcp6').splitlines()]
        ports = [int(r[1].split(':')[1], 16) for r in rows if r[3] == '0A' and r[7] == user and set(r[1].split(':')[0]) == {'0'}]
        if not ports:
            return False
        adb('forward', 'tcp:14240', f'tcp:{ports[0]}')
    return True


def state():
    return api('torrents')['torrents'][0]


def keeps_going(what, seconds=15):
    before = wait(f'{what}: the engine answers', state)
    assert before['status'] == 'downloading', before
    time.sleep(seconds * SLOW)
    after = wait(f'{what}: the engine still answers', state)
    moved = after['downloaded'] - before['downloaded']
    if moved < LIMIT * seconds * SLOW / 6:
        print(before, after)
        fail(f'{what}: only {moved} bytes in {seconds * SLOW:.0f} s')
    healthy(what, downloading=True)
    passed(f'{what} ({moved // 1000} KB more in {seconds * SLOW:.0f} s)')


def in_foreground():
    return 'isForeground=true' in shell(f'dumpsys activity services {APP}')


def process():
    return shell(f'pidof {APP}', ok=False)


def screen():
    for _ in range(3):
        shell('uiautomator dump /data/local/tmp/ui.xml', ok=False)
        found = shell('cat /data/local/tmp/ui.xml', ok=False)
        # The emulated phone's own system sometimes freezes for a moment.
        wait_button = re.search(r'resource-id="android:id/aerr_wait"[^>]*?bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', found)
        if not wait_button or APP in found:
            return found
        left, top, right, bottom = map(int, wait_button.groups())
        shell(f'input tap {(left + right) // 2} {(top + bottom) // 2}')
        time.sleep(3)
    return found


def find(text):
    """The middle of whatever shows this text."""
    for match in re.finditer(rf'(?:text|content-desc)="{text}"[^>]*?bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', screen()):
        left, top, right, bottom = map(int, match.groups())
        if right - left > 4 and bottom - top > 4:  # what is scrolled away has no size
            return (left + right) // 2, (top + bottom) // 2


def picture(name):
    """Keeps what is on the screen, to look at later."""
    shown = subprocess.run([ADB, 'exec-out', 'screencap', '-p'], capture_output=True, timeout=60 * SLOW).stdout
    with open(f'{name}.png', 'wb') as file:
        file.write(shown)


def colours(*places):
    """The colours of the screen at these places, given as parts of its width and height."""
    raw = subprocess.run([ADB, 'exec-out', 'screencap'], capture_output=True, timeout=60 * SLOW).stdout
    if len(raw) < 1000:
        still_there('a picture of the screen')
        raise ValueError('no picture of the screen')
    width, height = struct.unpack('<II', raw[:8])
    start = len(raw) - width * height * 4
    at = [start + (int(y * (height - 1)) * width + int(x * (width - 1))) * 4 for x, y in places]
    return ['#%02x%02x%02x' % tuple(raw[i:i + 3]) for i in at]


def ground():
    """Behind the status bar, in the page, and behind the navigation bar."""
    return colours((.5, .004), (.012, .5), (.05, .997))


def find_id(name):
    match = re.search(rf'resource-id="{name}"[^>]*?bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', screen())
    if match:
        left, top, right, bottom = map(int, match.groups())
        return (left + right) // 2, (top + bottom) // 2


def tap(text):
    x, y = wait(f'"{text}" is on the screen', lambda: find(text))
    shell(f'input tap {x} {y}')


def scroll_to(text):
    """Scrolls down until this is well inside the screen."""
    width, height = map(int, re.findall(r'(\d+)x(\d+)', shell('wm size'))[-1])

    def inside():
        there = find(text)
        if there and there[1] < height * 0.8:
            return True
        shell(f'input swipe {width // 2} {height * 7 // 10} {width // 2} {height * 4 // 10} 500')
        time.sleep(1.5)

    wait(f'"{text}" can be scrolled to', inside)


def press(text):
    """Presses a button of the app's notification, unfolding the notification first if needed."""
    def middle(bounds):
        left, top, right, bottom = map(int, bounds)
        return (left + right) // 2, (top + bottom) // 2

    def there():
        button = find(text)
        if button:
            return button
        shell('cmd statusbar expand-notifications')
        time.sleep(2)
        title = find('(?i:downloading .* torrents?|everything is paused|picking up .*)')
        folds = re.findall(r'resource-id="android:id/expand_button"[^>]*?bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', screen())
        if title and folds and not find(text):
            x, y = min(map(middle, folds), key=lambda at: abs(at[1] - title[1]))
            shell(f'input tap {x} {y}')
            time.sleep(2)

    # It slides into place, which takes a while on a busy phone. Tapped once, when it stands still.
    x, y = wait(f'"{text}" is in the notification', there, 90)
    for _ in range(20):
        time.sleep(1.5)
        now = find(text)
        if now == (x, y):
            break
        x, y = now or (x, y)
    print('    tapping', text, 'at', (x, y))
    shell(f'input tap {x} {y}')


def ready():
    wait('the phone has started', lambda: shell('getprop sys.boot_completed', ok=False) == '1', 240)
    adb('root', ok=False)
    time.sleep(3)
    adb('wait-for-device')
    # The storage appears a little later than the phone itself.
    wait('the storage is there', lambda: 'Download' in shell('ls /sdcard', ok=False), 120)


def check_files(torrent, folder):
    for file in torrent['files']:
        size = shell(f"stat -c %s '{folder}/" + file['path'].replace("'", "'\\''") + "'")
        assert int(size) == file['length'], file


def install_and_start(app=None):
    if process():
        will_end()
    adb('install', '-r', app or sys.argv[1], time_limit=300)
    if int(shell('getprop ro.build.version.sdk')) >= 33:
        shell(f'pm grant {APP} android.permission.POST_NOTIFICATIONS')
    shell(f'dumpsys deviceidle whitelist +{APP}')
    shell(f'am start -W -n {APP}/.MainActivity')
    wait('the engine starts', engine, 90)


def again():
    """Adds the same torrent as before."""
    if len(sys.argv) > 2:
        with open(sys.argv[2], 'rb') as file:
            api('torrents', file.read(), kind='application/x-bittorrent')
    else:
        api('search', {'id': PICKED['id'], 'title': PICKED['title'], 'source': PICKED.get('source') or ''})


def seen():
    """What the owner sees and has set. Leaves out what changes by the second."""
    settings = {k: v for k, v in api('settings').items() if not k.startswith('total') and k != 'freeSpace'}
    keep = ('name', 'torrentName', 'status', 'length', 'folder', 'order', 'downloadLimit', 'uploadLimit', 'addedAt', 'magnet', 'fileCount')
    torrents = {}
    for t in api('torrents')['torrents']:
        there = api(f'torrents/{t["infoHash"]}')
        torrents[t['infoHash']] = {k: there[k] for k in keep}
        torrents[t['infoHash']]['files'] = [(f['path'], f['length'], f['wanted']) for f in there['files']]
        torrents[t['infoHash']]['progress'] = there['progress']
    return settings, torrents


def update(older):
    """Installs this version over an older one that is in use."""
    will_end()
    adb('uninstall', APP)
    install_and_start(older)
    api('settings', {'downloadLimit': LIMIT, 'uploadLimit': 60_000, 'atOnce': 2, 'seedRatio': 2, 'seedMinutes': 1440, 'batterySaver': True,
                     'night': True, 'nightFrom': 60, 'nightTo': 65, 'nightDown': 90_000})
    again()
    film = state()['infoHash']
    wait('some of it is there', lambda: api(f'torrents/{film}')['progress'] > .05, 120)
    api(f'torrents/{film}/name', {'name': 'My own name'})
    api(f'torrents/{film}/limits', {'downloadLimit': 100_000, 'uploadLimit': 40_000})
    api(f'torrents/{film}/pause', {}, 'POST')
    api('create?name=My%20holiday.mp4', bytes(range(256)) * 4000, kind='application/octet-stream')
    wait('both are there, one of them paused', lambda: sorted(t['status'] for t in api('torrents')['torrents']) == ['paused', 'seeding'], 60)
    time.sleep(5)
    settings, torrents = seen()
    install_and_start()
    wait('both are there again', lambda: sorted(t['status'] for t in api('torrents')['torrents']) == ['paused', 'seeding'], 60)
    new_settings, new_torrents = seen()
    for key, value in settings.items():
        assert new_settings[key] == value, (key, value, new_settings[key])
    assert new_torrents.keys() == torrents.keys(), new_torrents
    for info, then in torrents.items():
        now = new_torrents[info]
        assert now.pop('progress') >= then.pop('progress') - .001, (now, then)
        assert now == then, (now, then)
    api(f'torrents/{film}/resume', {}, 'POST')
    reached = api(f'torrents/{film}')['downloaded']
    wait('it goes on from there', lambda: api(f'torrents/{film}')['downloaded'] > reached + 500_000, 90)
    passed('installed over the version before, with the list and the settings kept')


def main():
    ready()
    adb('uninstall', APP, ok=False)
    shell('rm -rf /sdcard/Download/ElectroMagnet')
    adb('install', '-r', sys.argv[1], time_limit=300)
    version = int(shell('getprop ro.build.version.sdk'))
    if version >= 33:
        shell(f'pm grant {APP} android.permission.POST_NOTIFICATIONS')
    shell(f'am start -W -n {APP}/.MainActivity')
    wait('the engine starts', engine, 90)
    viewer = re.search(r'Current WebView package[^:]*: \(([^)]*)\)', shell('dumpsys webviewupdate'))
    passed(f'the app starts (Android API {version}, web viewer {viewer and viewer[1]})')
    listening = shell('cat /proc/net/tcp').lower()
    assert '0100007f:2253' in listening and '00000000:2253' not in listening, 'the engine must only answer inside the phone'
    passed('the engine only answers inside the phone')

    # Nothing in the list yet: the first screen, and the bar at the bottom.
    for text in ('No torrents', 'Paste a magnet link', 'Choose a .torrent file', 'Search', 'Add a torrent', 'Settings'):
        wait(f'"{text}" is on the first screen', lambda: find(text), 60)
    picture('first')
    tap('Add a torrent')
    wait('the block opens the screen to add', lambda: find('Share a file of your own'), 30)
    shell('input keyevent BACK')
    wait('Back closes it', lambda: find('No torrents') and not find('Share a file of your own'), 30)
    passed('the first screen says what to do')

    api('settings', {'downloadLimit': LIMIT})
    if len(sys.argv) > 2:
        with open(sys.argv[2], 'rb') as file:
            api('torrents', file.read(), kind='application/x-bittorrent')
    else:
        # The Internet Archive is sometimes too busy for a moment.
        found = wait('the search answers', lambda: api('search?kind=video&q=nosferatu')['results'], 120)
        pick = min((r for r in found if (r.get('size') or 0) > 60_000_000), key=lambda r: r['size'])
        print(f'    {len(found)} results, picked {pick["title"]} ({pick["size"] // 1_000_000} MB)')
        PICKED.update(pick)
        api('search', {'id': pick['id'], 'title': pick['title'], 'source': pick.get('source') or ''})
        passed('search and add, from the real Internet Archive')
    wait('the download starts', lambda: state()['downloaded'] > 0, 120)
    passed('the download starts')

    wait('it asks to run in the background', lambda: 'RequestIgnoreBatteryOptimizations' in shell('dumpsys activity activities'), 30)
    tap('(?i:allow)')
    wait('the battery saver leaves it alone', lambda: APP in shell('dumpsys deviceidle whitelist'), 20)
    passed('it asks once to run in the background, and that works')
    wait('the notification', in_foreground, 20)
    keeps_going('app open')

    shell('input keyevent HOME')
    keeps_going('another app on the screen')

    # Rules about the phone, and the button in the notification.
    api('settings', {'wifiOnly': True})
    shell('svc wifi disable')
    wait('it stops without Wi-Fi', lambda: state()['status'] == 'waiting' and state()['waitingFor'] == 'wifi', 40)
    assert in_foreground(), 'it must stay ready to go on'
    assert 'electromagnet:download' not in shell('dumpsys power | grep -A20 "Wake Locks"', ok=False), 'the phone may sleep'
    time.sleep(3)
    before = api('settings')['totalDown']
    time.sleep(8)
    assert api('settings')['totalDown'] == before, 'nothing may arrive over mobile data'
    shell('svc wifi enable')
    wait('it goes on with Wi-Fi', lambda: state()['status'] == 'downloading', 90)
    api('settings', {'wifiOnly': False, 'batterySaver': True})
    shell('dumpsys battery unplug; dumpsys battery set level 18')
    wait('it stops with a low battery', lambda: state()['waitingFor'] == 'battery', 40)
    passed('it waits for Wi-Fi, and stops with a low battery')
    shell('dumpsys battery reset')
    wait('it goes on with the charger', lambda: state()['status'] == 'downloading', 40)
    api('settings', {'batterySaver': False})
    shell('cmd statusbar expand-notifications')
    press('(?i:pause)')
    wait('the notification pauses everything', lambda: state()['waitingFor'] == 'all', 30)
    press('(?i:resume)')
    wait('and lets it go on', lambda: state()['status'] == 'downloading', 40)
    shell('cmd statusbar collapse')
    keeps_going('after waiting for Wi-Fi, the battery and the notification')

    shell('input keyevent SLEEP; dumpsys battery unplug; dumpsys deviceidle enable; dumpsys deviceidle force-idle deep')
    assert shell('dumpsys deviceidle get deep') == 'IDLE'
    keeps_going('screen off and the phone in deep sleep', 30)
    shell('dumpsys deviceidle unforce; dumpsys battery reset; input keyevent WAKEUP; wm dismiss-keyguard')

    shell(f'am start -W -n {APP}/.MainActivity; input keyevent HOME')
    task = re.search(rf'taskId=(\d+).*?{APP}|#(\d+)[^\n]*{APP}', shell('am stack list'))
    old = process()
    will_end()
    shell(f'am stack remove {task[1] or task[2]}')
    time.sleep(3)
    assert f'{APP}/.MainActivity' not in shell('am stack list'), 'the app should be closed'
    keeps_going('app swiped away' + ('' if process() == old else ' (restarted)'))

    shell('cmd alarm set-timezone Asia/Tokyo', ok=False)
    old = process()
    will_end()
    shell(f'kill -9 {old}')
    wait('Android restarts it', lambda: process() not in ('', old), 60)
    wait('the engine is back', engine, 60)
    wait('it carries on', lambda: state()['status'] == 'downloading' and in_foreground(), 60)
    # Only whole pieces count, and those on their way begin again.
    keeps_going('killed by Android, then restarted by itself', 45)

    # The slower hours follow the phone's own clock: now is within them, an hour ago isn't.
    hours, minutes = map(int, shell('date +%H:%M').split(':'))
    now = hours * 60 + minutes
    api('settings', {'night': True, 'nightFrom': (now - 5) % 1440, 'nightTo': (now + 60) % 1440, 'nightDown': 30_000})
    wait('it is slower at night', lambda: state()['downloadSpeed'] < 60_000, 60)
    api('settings', {'nightFrom': (now - 120) % 1440, 'nightTo': (now - 60) % 1440})
    wait('and fast again later', lambda: state()['downloadSpeed'] > 90_000, 90)
    api('settings', {'night': False})
    passed("other limits at night, by the phone's clock")

    will_end()
    adb('reboot')
    time.sleep(10)
    adb('wait-for-device', time_limit=300)
    ready()
    wait('it starts with the phone', process, 120)
    wait('the engine is back', engine, 90)
    wait('it carries on', lambda: state()['status'] == 'downloading' and in_foreground(), 90)
    keeps_going('phone restarted, app never opened', 45)

    # A phone is busy for a while after it starts, and emulated ones much more so.
    settled = time.time() + 180 * SLOW
    while time.time() < settled and float(shell('cat /proc/loadavg').split()[0]) > 4:
        time.sleep(5)
    print('    load:', shell('cat /proc/loadavg'))
    shell(f'input keyevent WAKEUP; wm dismiss-keyguard; am start -W -n {APP}/.MainActivity')
    name = '[^"]*' + re.escape(state()['name'].split('.')[0].split(' ')[0]) + '[^"]*'
    # Android 13 and 14 come with web viewers that hide the page from screen readers, and so
    # from this test, whenever it keeps changing. There it is paused first, and then resumed.
    hidden = version in (33, 34)
    if hidden:
        api(f'torrents/{state()["infoHash"]}/pause', {}, 'POST')
    x, y = wait('the torrent is on the screen', lambda: find(name), 60)
    shell(f'input swipe {x} {y} {x} {y} 900')
    wait('holding it opens the menu', lambda: find('Remove and delete files'), 30)
    for line in ('Resume' if hidden else 'Pause', 'Details', 'Copy magnet link', 'Remove from the list'):
        assert find(line), line
    picture('menu')
    # Drawing it has brought down emulated phones before.
    for _ in range(10):
        shell('input keyevent BACK')
        time.sleep(1)
        shell(f'input swipe {x} {y} {x} {y} 900')
        time.sleep(1)
    wait('the menu still opens', lambda: find('Remove and delete files'), 30)
    passed('the menu opens ten times in a row')
    # The details, with their tabs.
    tap('Details')
    wait('the details open', lambda: find('Trackers'), 30)
    picture('details')
    for _ in range(10):
        shell('input keyevent BACK')
        time.sleep(1)
        shell(f'input tap {x} {y}')
        time.sleep(1)
    wait('the details still open', lambda: find('Trackers'), 30)
    passed('the details open ten times in a row')
    tap('Trackers')
    answers = '(?:Working|No answer yet)[^"]*'
    wait('the trackers', lambda: find(answers), 30)
    tap('Peers')
    wait('the peers take their place', lambda: find('Trackers') and not find(answers), 30)
    passed('the details take turns')
    shell('input keyevent BACK')
    wait('Back leads to the list', lambda: not find('Trackers'), 30)
    time.sleep(1)
    x, y = wait('the torrent is on the screen', lambda: find(name), 60)
    shell(f'input swipe {x} {y} {x} {y} 900')
    if hidden:
        tap('Resume')
        wait('resume works', lambda: state()['status'] == 'downloading', 30)
        api(f'torrents/{state()["infoHash"]}/pause', {}, 'POST')
    else:
        tap('Pause')
    wait('pause works', lambda: state()['status'] == 'paused', 20)
    wait('the notification goes away', lambda: not in_foreground(), 20)
    passed('press and hold opens the menu, and Pause works')

    api('settings', {'downloadLimit': -1})
    api(f'torrents/{state()["infoHash"]}/resume', {}, 'POST')
    shell('input keyevent HOME')
    wait('it finishes', lambda: state()['status'] == 'seeding', 400)
    wait('it says so', lambda: 'pkg=' + APP in shell('dumpsys notification --noredact') and 'Finished downloading' in shell('dumpsys notification --noredact'), 30)
    wait('the phone may sleep again', lambda: not in_foreground() and 'electromagnet:download' not in shell('dumpsys power | grep -A20 "Wake Locks"', ok=False), 30)
    passed('it finishes in the background, says so, and lets the phone sleep')

    folder = '/sdcard/Download/ElectroMagnet' if version >= 30 else f'/sdcard/Android/data/{APP}/files/Download'
    torrent = api(f'torrents/{state()["infoHash"]}')
    check_files(torrent, folder)
    passed(f'all {len(torrent["files"])} files are in Downloads')

    shell(f'am start -W -n {APP}/.MainActivity')
    x, y = wait('the torrent is on the screen', lambda: find(name), 60)
    shell(f'input tap {x} {y}')
    wait('its details say it is complete', lambda: find('100%') and find('Complete') and find('Stop seeding'), 60)
    picture('complete')
    shell('input keyevent BACK')
    wait('Back leads to the list', lambda: not find('Trackers'), 30)
    passed('the details of a finished torrent show all of it')
    x, y = wait('the torrent is on the screen', lambda: find(name), 60)
    shell(f'input swipe {x} {y} {x} {y} 900')
    tap('Remove and delete files')
    tap('Tap again to delete the files')
    wait('it is gone', lambda: not api('torrents')['torrents'], 20)
    wait('the files are gone', lambda: not shell(f'find {folder} -type f', ok=False), 20)
    passed('remove and delete files')

    # Black in the dark, or grey. The strips behind the bars of the phone follow the page.
    shell('cmd uimode night yes')
    wait('the dark mode is black', lambda: ground() == ['#000000'] * 3, 60)
    picture('black')

    def grey_switch():
        tap('Settings')
        scroll_to('Grey dark mode')
        tap('Grey dark mode')
        time.sleep(1)
        shell('input keyevent BACK')

    grey_switch()
    wait('and grey with the switch', lambda: ground() == ['#252628'] * 3, 60)
    picture('grey')
    will_end()
    shell(f'am force-stop {APP}; am start -W -n {APP}/.MainActivity')
    wait('the engine is back', engine, 90)
    wait('it stays grey', lambda: ground() == ['#252628'] * 3, 60)
    grey_switch()
    wait('and black again', lambda: ground() == ['#000000'] * 3, 60)
    shell('cmd uimode night no')
    wait('the light mode is as before', lambda: ground() == ['#f7f7f5'] * 3, 60)
    passed('black or grey in the dark, up to the edges of the screen')

    # A folder of your own, chosen with the phone's picker.
    shell('mkdir -p /sdcard/Download/Films')
    tap('Settings')
    scroll_to('Save to[^"]*')
    picture('settings')
    tap('Save to[^"]*')
    # The picker takes a moment to open, and more so to open a folder.
    wait('the picker opens', lambda: find('Films'))
    time.sleep(3 * SLOW)

    tries, chosen = [], ['Films']

    def inside():
        # The folder is open once nothing is listed in it.
        if find('(?i:no items)'):
            return True
        # The bar at the bottom covers the end of the list, so scroll up first.
        width, height = map(int, re.findall(r'(\d+)x(\d+)', shell('wm size'))[-1])
        shell(f'input swipe {width // 2} {height * 6 // 10} {width // 2} {height * 3 // 10} 400')
        time.sleep(2)
        tries.append(1)
        if len(tries) == 3 and find('(?i:create new folder)'):
            # Android 11's picker doesn't react to a machine's taps on folders, but it can make one.
            tap('(?i:create new folder)')
            time.sleep(3)
            shell('input text Series')
            tap('(?i:ok)')
            time.sleep(4)
            chosen[0] = 'Series'
            return find('(?i:no items)')
        there = find('Films')
        print('    Films at', there, 'of', (width, height))
        if there:
            # A real finger rests for a moment. Some versions ignore anything shorter.
            shell(f'input swipe {there[0]} {there[1]} {there[0]} {there[1]} 80')
            time.sleep(4)

    wait('the folder opens', inside)
    use = '(?i:use this folder|allow access to .*|select)'
    x, y = wait('the button to use it', lambda: find(use) or find_id('android:id/button1'), 30)
    shell(f'input tap {x} {y}')
    tap('(?i:allow)')
    wait('the folder is used', lambda: api('settings')['downloadDir'] == f'Download/{chosen[0]}', 30)
    again()
    wait('it finishes there', lambda: state()['status'] == 'seeding', 400)
    check_files(api(f'torrents/{state()["infoHash"]}'), f'/sdcard/Download/{chosen[0]}')
    passed('downloads go to a chosen folder')
    api('torrents/' + state()['infoHash'] + '?deleteFiles=1', method='DELETE')
    wait('those files are gone too', lambda: not shell(f'find /sdcard/Download/{chosen[0]} -type f', ok=False), 20)
    assert shell(f'ls -d /sdcard/Download/{chosen[0]}'), 'the chosen folder itself stays'
    passed('and are deleted from it')

    # Installed anew: files of the earlier installation are still there, but can't be touched.
    shell(f'am start -W -n {APP}/.MainActivity')
    api('settings', {'downloadLimit': LIMIT})
    install_and_start()
    again()
    wait('some of it is there', lambda: state()['progress'] > .05, 120)
    will_end()
    adb('uninstall', APP)
    install_and_start()
    again()
    wait('it downloads again', lambda: state()['progress'] > .05, 120)
    assert state()['error'] is None, state()
    path = api(f'torrents/{state()["infoHash"]}')['files'][0]['path']
    print(f'    saved as {path}')
    passed('works after uninstalling and installing it again')

    older = os.path.join(os.path.dirname(sys.argv[1]), 'before.apk')
    if os.path.exists(older):
        update(older)
    healthy('at the end')
    print('    how the app ended, by Android\'s records:', [(end[3], end[4], end[5]) for end in ends()] or 'none kept')
    passed('no crash, and no restart that the test did not ask for')
    print('ALL PASSED')


if __name__ == '__main__':
    main()
