#!/usr/bin/env python3
"""Someone to download from, for the simulator tests: makes a few torrents and
shares them on this computer.

  peer.py <folder> <port>

Writes the files to <folder>/shared, and a .torrent file and a magnet link for each.
"""
import hashlib
import math
import os
import random
import socket
import struct
import sys
import threading
import urllib.parse

PIECE = 64 * 1024
PART = 16 * 1024  # of a torrent's description, when it is sent
METADATA = 3  # our number for that extension


def encode(value):
    if isinstance(value, int):
        return b'i%de' % value
    if isinstance(value, str):
        value = value.encode()
    if isinstance(value, bytes):
        return b'%d:' % len(value) + value
    if isinstance(value, list):
        return b'l' + b''.join(map(encode, value)) + b'e'
    return b'd' + b''.join(encode(k) + encode(v) for k, v in sorted(value.items())) + b'e'


def decode(data, at=0):
    """Returns the value and where it ends."""
    kind = data[at:at + 1]
    if kind == b'i':
        end = data.index(b'e', at)
        return int(data[at + 1:end]), end + 1
    if kind in b'ld':
        items, at = [], at + 1
        while data[at:at + 1] != b'e':
            item, at = decode(data, at)
            items.append(item)
        return (items if kind == b'l' else dict(zip(items[::2], items[1::2]))), at + 1
    colon = data.index(b':', at)
    end = colon + 1 + int(data[at:colon])
    return data[colon + 1:end], end


def tone():
    """A steady tone of 20 seconds, as a WAV file."""
    rate = 8000
    samples = b''.join(struct.pack('<h', round(math.sin(i / rate * 440 * 2 * math.pi) * 8000)) for i in range(rate * 20))
    return b'RIFF' + struct.pack('<I', 36 + len(samples)) + b'WAVEfmt ' + struct.pack('<IHHIIHH', 16, 1, 1, rate, rate * 2, 2, 16) + b'data' + struct.pack('<I', len(samples)) + samples


class Torrent:
    def __init__(self, folder, name, files):
        """`files` is the contents, or a list of names and contents."""
        self.data = files if isinstance(files, bytes) else b''.join(body for _, body in files)
        pieces = b''.join(hashlib.sha1(self.data[i:i + PIECE]).digest() for i in range(0, len(self.data), PIECE))
        info = {'name': name, 'piece length': PIECE, 'pieces': pieces}
        if isinstance(files, bytes):
            info['length'] = len(files)
            save(os.path.join(folder, 'shared', name), files)
        else:
            info['files'] = [{'length': len(body), 'path': [file]} for file, body in files]
            for file, body in files:
                save(os.path.join(folder, 'shared', name, file), body)
        self.info = encode(info)
        self.hash = hashlib.sha1(self.info).digest()
        plain = os.path.join(folder, os.path.splitext(name)[0])
        save(plain + '.torrent', b'd4:info' + self.info + b'e')
        save(plain + '.magnet', f'magnet:?xt=urn:btih:{self.hash.hex()}&dn={urllib.parse.quote(name)}'.encode())


def save(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, 'wb') as file:
        file.write(data)


def receive(connection, length):
    data = b''
    while len(data) < length:
        more = connection.recv(min(length - len(data), 1 << 16))
        if not more:
            raise ConnectionError
        data += more
    return data


def send(connection, kind, data=b''):
    connection.sendall(struct.pack('>IB', 1 + len(data), kind) + data)


def share(connection, torrents):
    hello = receive(connection, 68)
    torrent = torrents.get(hello[28:48])
    if hello[:20] != b'\x13BitTorrent protocol' or not torrent:
        return
    connection.sendall(hello[:20] + b'\0\0\0\0\0\x10\0\0' + torrent.hash + b'-TS0001-' + os.urandom(12))
    send(connection, 20, b'\0' + encode({'m': {'ut_metadata': METADATA}, 'metadata_size': len(torrent.info)}))
    count = -(-len(torrent.data) // PIECE)
    send(connection, 5, bytes(sum(0x80 >> bit for bit in range(8) if byte * 8 + bit < count) for byte in range(-(-count // 8))))
    send(connection, 1)  # "you may ask"
    theirs = None
    while True:
        length, = struct.unpack('>I', receive(connection, 4))
        if not length:
            continue
        message = receive(connection, length)
        if message[0] == 6:
            piece, start, size = struct.unpack('>III', message[1:13])
            at = piece * PIECE + start
            send(connection, 7, message[1:9] + torrent.data[at:at + size])
        elif message[0] == 20 and message[1] == 0:
            theirs = decode(message, 2)[0].get(b'm', {}).get(b'ut_metadata')
        elif message[0] == 20 and message[1] == METADATA and theirs:
            asked = decode(message, 2)[0]
            if asked[b'msg_type'] == 0:
                part = asked[b'piece']
                head = encode({'msg_type': 1, 'piece': part, 'total_size': len(torrent.info)})
                send(connection, 20, bytes([theirs]) + head + torrent.info[part * PART:(part + 1) * PART])


def serve(connection, torrents):
    try:
        share(connection, torrents)
    except (OSError, ValueError, struct.error):
        pass
    finally:
        connection.close()


def main():
    folder, port = sys.argv[1], int(sys.argv[2])
    noise = random.Random(os.urandom(8)).randbytes
    all_of_them = [
        Torrent(folder, 'first test file.bin', noise(24 << 20)),
        Torrent(folder, 'second test file.bin', noise(8 << 20)),
        Torrent(folder, 'test tone.wav', tone()),
        Torrent(folder, 'three files', [('one.bin', noise(3 << 20)), ('two.bin', noise(2 << 20)), ('three.bin', noise(1 << 20))]),
    ]
    torrents = {t.hash: t for t in all_of_them}
    listener = socket.create_server(('127.0.0.1', port))
    print('ready', flush=True)
    while True:
        connection, _ = listener.accept()
        threading.Thread(target=serve, args=(connection, torrents), daemon=True).start()


main()
