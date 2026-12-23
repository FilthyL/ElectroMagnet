#!/usr/bin/env python3
"""Opens the app for the first time again and again, to see whether the phone can draw it."""
import subprocess
import sys
import time

import test

variant = sys.argv[2]
test.ready()
test.adb('install', '-r', sys.argv[1], time_limit=300)


def run(command):
    done = subprocess.run([test.ADB, 'shell', command], capture_output=True, text=True, timeout=120)
    return done.returncode == 0 and 'no devices' not in done.stderr


start = time.time()
turn = 0
while turn < 45 and time.time() - start < 900:
    turn += 1
    fine = run(f'pm clear {test.APP}') and run(f'pm grant {test.APP} android.permission.POST_NOTIFICATIONS')
    fine = fine and run(f'am start -W -n {test.APP}/.MainActivity --es v {variant}')
    time.sleep(7)
    if turn == 1:
        test.wait('the first screen', lambda: test.find('Paste a magnet link'), 60)
        test.picture('first')
    if not fine or not run('true'):
        raise SystemExit(f'THE PHONE IS GONE with {variant}, at start {turn}')
print(f'FINE with {variant}: {turn} first starts')
