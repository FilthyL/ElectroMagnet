# appleechers

A good-looking torrent client you run on your computer and control from your iPhone.
Signal yellow on black or white, following your phone's light and dark mode. Messy names like `Some.Film.1968.1080p-GRP` are shown as clean titles, and each torrent has a live map of the pieces that have arrived.

![Screens, shown with sample torrents](docs/screens.png)

## Why it runs on your computer

Apple doesn't allow torrent clients in the App Store, and iOS stops apps from downloading in the background.
So the downloading happens on your computer, and your iPhone gets a full-screen app (added to the Home Screen from Safari) to control it.
You can add magnet links or `.torrent` files, pause, resume and remove torrents, set speed limits, and play or save finished files on the phone.

## Try it on your iPhone

You need Node.js 20 or newer on your computer (from nodejs.org). In this folder, run:

```bash
npm install
```

```bash
npm start
```

1. Put your iPhone on the same Wi-Fi as the computer.
2. Point the iPhone Camera at the QR code shown in the terminal. Safari opens the app and signs you in.
3. To get an app icon: tap **Share**, then **Add to Home Screen**.
4. The Home Screen app keeps its own login, separate from Safari. In Safari, open **Settings → Get a pairing code**, then type that code into the Home Screen app.

If the phone can't connect, allow Node through your computer's firewall when it asks. You can also type the address the terminal shows (for example `http://192.168.1.20:8787`) into Safari, and paste the access key.

### Settings (environment variables)

| Variable | Default | What it does |
| --- | --- | --- |
| `PORT` | `8787` | Web port |
| `HOST` | `0.0.0.0` | Address to listen on. Use `127.0.0.1` to allow this computer only |
| `DOWNLOAD_DIR` | `./downloads` | Where files are saved |
| `DATA_DIR` | `./data` | Access key, sessions and torrent list |
| `ALLOWED_HOSTS` | (empty) | Extra host names you open the app by, comma separated |
| `TLS_CERT`, `TLS_KEY` | (empty) | Serve over HTTPS with your own certificate |
| `NAT_TRAVERSAL` | off | Set to `1` to let the client open a port on your router (UPnP) |

`npm start -- --reset-key` makes a new access key and signs out every device.

## Security

These are the protections built in. `npm test` covers most of them.

- **Sign-in.** A random 192-bit access key is created on first run and stored with owner-only file permissions. Sessions use `HttpOnly`, `SameSite=Strict` cookies. Pairing codes work once and expire after 10 minutes.
- **Brute force.** After 10 wrong guesses from one address, sign-in is locked for 15 minutes. There is also a global limit.
- **Other websites can't control it.** Every change needs a custom header and a matching `Origin` (CSRF protection). The server only answers to IP addresses, `localhost`, `*.local`, `*.ts.net` and `ALLOWED_HOSTS`, which blocks DNS-rebinding attacks.
- **No script injection.** Torrent names and file names are only ever shown as text, never as HTML. There is a strict Content-Security-Policy with no inline scripts. Downloaded files are served sandboxed, and only as media or downloads.
- **Malicious torrents.**
  - File paths are checked twice (when the torrent is added, and again in the storage layer), so nothing can be written outside the downloads folder.
  - Trackers, web seeds and "exact source" links that point at your own network are dropped.
  - Tracker and web seed requests over HTTP are checked against private IP ranges, including after DNS lookups and redirects, so a torrent can't use them to probe your router or other devices. UDP and WebSocket trackers are only checked by address, not after the DNS lookup.
  - Peer addresses hard-coded into magnet links are ignored.
  - Uploads are limited in size, file count and piece size.
- **Dependencies.** `npm audit` flags the `ip` package, but only the tracker *server* code uses it, and this app never runs that code.

**Please don't** port-forward this app to the internet. To use it away from home, use a private network such as Tailscale (`*.ts.net` names are already allowed).
Torrenting shares your IP address with other peers; that's how the protocol works.
Only download things you have the right to download.
