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
    """True if the phone did it. An answer that never comes counts as a phone that hangs."""
    try:
        done = subprocess.run([test.ADB, 'shell', command], capture_output=True, text=True, timeout=60)
    except subprocess.TimeoutExpired:
        print('    no answer to', command)
        return False
    return done.returncode == 0


start = time.time()
turn = 0
while turn < 50 and time.time() - start < 1200:
    turn += 1
    fine = run(f'pm clear {test.APP}') and run(f'pm grant {test.APP} android.permission.POST_NOTIFICATIONS')
    fine = fine and run(f'am start -n {test.APP}/.MainActivity --es v {variant}')  # doesn't wait for it to be drawn
    time.sleep(7)
    if turn == 1:
        add = test.wait('the block that adds', lambda: test.find('Add a torrent'), 60)
        settings = test.wait('the settings', lambda: test.find('Settings'), 60)
        test.picture('first')
    for x, y in (add, settings):
        fine = fine and run(f'input tap {x} {y}')
        time.sleep(1)
        fine = fine and run('input keyevent BACK')
        time.sleep(1)
    if not fine:
        test.still_there(f'start {turn} with {variant}')
        raise SystemExit(f'THE PHONE HANGS with {variant}, at start {turn}')
test.still_there('the end')
print(f'FINE with {variant}: {turn} first starts')
