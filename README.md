<p align="center"><img src="public/icons/icon.svg" width="112" alt="Electromagnet logo"></p>
<h1 align="center">Electromagnet</h1>
<p align="center">A torrent client that runs on your computer, with your iPhone or Android phone as the remote.</p>

It follows your phone's light and dark mode. Messy names like `Some.Film.1968.1080p-GRP` are shown as clean titles, and each torrent has a live map of the pieces that have arrived.

![Screens, shown with sample torrents](docs/screens.png)

## How it works

The downloading happens on your computer, so it keeps going when your phone is locked, and your phone is a full-screen remote for it.
(Apple doesn't allow torrent clients in the App Store, so this is also what makes it work on an iPhone.)
You can search for torrents, add magnet links or `.torrent` files, pause, resume and remove torrents, set speed limits, and play or save finished files on the phone.

## Search

Tap **Search or add a torrent** and type. Results come from the [Internet Archive](https://archive.org): free films, music, books and software, nearly all available as torrents.
Your computer does the searching, so your phone never contacts other sites. Archive torrents include every format of an item, so they can be large.

**Add your own sources.** In the add screen, tap **Search sources** and paste a link to a site. If the site publishes a torrent RSS or Atom feed, the app finds it, and its torrents show up in your searches.
It searches what's in the feed, which on most sites is the newest items rather than the whole catalogue. Sites without a feed can't be added.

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

## Android app

The `android/` folder is a small native app. On top of what the web version does, it opens magnet links and `.torrent` files from any other app, and saves files to Downloads. It needs Android 10 or newer.

To build it, open the `android` folder in Android Studio, or, with the Android SDK installed, run this inside it:

```bash
./gradlew assembleRelease
```

The app is written to `android/app/build/outputs/apk/release/app-release.apk`. Copy it to your phone and open it to install. Android will ask you to allow installing from that app.

1. Start Electromagnet on your computer (`npm start`) and put the phone on the same Wi-Fi.
2. Open the app and type the "On your phone" address from the terminal, for example `192.168.1.20:8787`.
3. Enter the access key, or a pairing code.

To switch computers, sign out in Settings, then press Back.

Without your own signing key the app is signed with that computer's debug key. That's fine for your own phone, but Android only accepts updates signed with the same key. `android/app/build.gradle` explains how to use your own.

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
- **Search.** Built-in search only contacts `https://archive.org` and its subdomains, refuses redirects anywhere else, limits how much it reads, and strips anything typed down to plain words. Pictures are checked by their contents.
- **Your own sources.** Only public `https` addresses are contacted, and redirects are held to the same rule. Feeds are read without an XML parser, so there are no entities or includes to abuse, and they are limited in size. The link is stored on your computer and never sent back to the phone, in case it contains a personal key.
- **Android app.** The page gets no access to the phone, and the app won't open any address but your computer's. Plain `http` is refused for anything outside your local or private network. Links from other apps only fill in the add screen; nothing downloads until you confirm.
- **Dependencies.** `npm audit` flags the `ip` package, but only the tracker *server* code uses it, and this app never runs that code.

**Please don't** port-forward this app to the internet. To use it away from home, use a private network such as Tailscale (`*.ts.net` names are already allowed).
Torrenting shares your IP address with other peers; that's how the protocol works.
Only download things you have the right to download.
