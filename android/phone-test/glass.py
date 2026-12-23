#!/usr/bin/env python3
"""Opens the menu of a torrent again and again, to see whether the phone can draw it."""
import subprocess
import sys
import time

import test

test.ready()
test.adb('install', '-r', sys.argv[1], time_limit=300)
test.shell(f'pm grant {test.APP} android.permission.POST_NOTIFICATIONS')
test.shell(f'dumpsys deviceidle whitelist +{test.APP}')
test.shell(f'am start -W -n {test.APP}/.MainActivity')
test.wait('the engine starts', test.engine, 90)
test.api('create?name=film.mp4', bytes(3_000_000), kind='application/octet-stream')
test.wait('it is shared', lambda: test.state()['status'] == 'seeding', 60)
time.sleep(5)
x, y = test.wait('it is on the screen', lambda: test.find('film[^"]*'), 60)
hold = f'input swipe {x} {y} {x} {y} 900'
print(hold)
for turn in range(1, 41):
    for command in (hold, 'true', 'input keyevent BACK'):
        done = subprocess.run([test.ADB, 'shell', command], capture_output=True, text=True, timeout=120)
        time.sleep(1)
        if done.returncode:
            raise SystemExit(f'THE PHONE IS GONE after opening the menu {turn} times')
    if turn == 1:
        test.shell(hold)
        test.wait('the menu opens', lambda: test.find('Remove and delete files'), 40)
        test.shell('input keyevent BACK')
print('FINE: opened 40 times')
