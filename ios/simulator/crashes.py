#!/usr/bin/env python3
"""Shows what crashed in the simulator since a moment: crashes.py <seconds since 1970>"""
import glob
import json
import os
import sys

for path in sorted(glob.glob(os.path.expanduser('~/Library/Logs/DiagnosticReports/**/*.ips'), recursive=True), key=os.path.getmtime)[-8:]:
    if os.path.getmtime(path) < float(sys.argv[1]):
        continue
    with open(path, encoding='utf-8', errors='replace') as file:
        file.readline()  # a summary
        try:
            report = json.loads(file.read())
        except ValueError:
            print('Crashed:', os.path.basename(path))
            continue
    print('Crashed:', report.get('procName'), json.dumps(report.get('exception')), json.dumps(report.get('termination')), json.dumps(report.get('asi'))[:600])
    images = report.get('usedImages', [])
    for frame in report.get('lastExceptionBacktrace') or next((t['frames'] for t in report.get('threads', []) if t.get('triggered')), []):
        print('   ', images[frame['imageIndex']].get('name'), frame.get('symbol'))
