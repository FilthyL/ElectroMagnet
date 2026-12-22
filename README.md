<p align="center"><img src="public/icons/icon.svg" width="112" alt="ElectroMagnet logo"></p>
<h1 align="center">ElectroMagnet</h1>
<p align="center">A torrent client for Android and iPhone that downloads on the phone itself.</p>
<p align="center"><b><a href="https://github.com/FilthyL/ElectroMagnet/releases">Download for Android and iPhone</a></b></p>

It follows your phone's light and dark mode. Messy names like `Some.Film.1968.1080p-GRP` are shown as clean titles, and each torrent has a live map of the pieces that have arrived.

![Screens, shown with sample torrents](docs/screens.png)

## How it works

- **Android:** the app has the whole torrent engine inside it. Nothing else is needed.
- **iPhone:** the same, but Apple doesn't allow torrent clients in the App Store, so you install the app with a sideloading tool. Or run the engine on your computer and use the phone as a full-screen remote for it.

You can search for torrents, add magnet links or `.torrent` files, pause, resume and remove torrents, set speed limits, and play or save finished files on the phone.

## Search

Tap **Search or add a torrent** and type. Results come from the [Internet Archive](https://archive.org): free films, music, books, games and software, nearly all available as torrents.
The engine does the searching; the page itself never contacts other sites. Archive torrents include every format of an item, so they can be large.

**Add your own sources.** In the add screen, tap **Search sources** and paste a link to a site. If the site publishes a torrent RSS or Atom feed, the app finds it, and its torrents show up in your searches.
It searches what's in the feed, which on most sites is the newest items rather than the whole catalogue. Sites without a feed can't be added.

## Android

Download `electromagnet.apk` from the newest [release](https://github.com/FilthyL/ElectroMagnet/releases) on your phone, open it, and allow the install when Android asks. It needs Android 11 or newer to save to the public Downloads folder; on Android 10, files stay in the app's own folder.

- Files are saved to **Downloads/ElectroMagnet**, and can be opened in any other app.
- Downloads continue with the app closed or the screen off, with a notification showing progress. Seeding only happens while the app is open or something is downloading.
- Magnet links and `.torrent` files opened anywhere on the phone open in it.
- It uses mobile data if there's no Wi-Fi.
- It connects to ordinary TCP peers. WebRTC and uTP peers need parts that don't exist for Android.

## iPhone

Download the `.ipa` file from the newest iPhone [release](https://github.com/FilthyL/ElectroMagnet/releases) and install it with a sideloading tool, such as [AltStore](https://altstore.io), [SideStore](https://sidestore.io) or [Sideloadly](https://sideloadly.io), and your own Apple ID. With a free Apple ID, the app has to be refreshed with that tool every 7 days. It needs iOS 16.4 or newer.

- Files are saved to **On My iPhone → ElectroMagnet** in the Files app, and can be opened in any other app. They aren't part of iCloud backups.
- Keep the app open while downloading. iOS pauses it about half a minute after you leave it or lock the phone, and it carries on when you come back. The screen stays on while something is downloading.
- Magnet links and `.torrent` files opened anywhere on the phone open in it.
- It uses mobile data if there's no Wi-Fi.
- It connects to ordinary TCP peers, like the Android app. It doesn't look for peers on your own Wi-Fi, because that needs a permission from Apple.

## iPhone, with your computer

This way nothing has to be sideloaded, and downloads continue with the phone locked. You need Node.js 20 or newer on your computer (from nodejs.org). In this folder, run:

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

## Settings on the computer (environment variables)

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
- **Android app.** The engine answers only inside the phone, and only to requests with a random key kept in the app's private storage. The page gets no access to the phone and can't open other addresses. Other apps can read a downloaded file only when you open it with them. Links from other apps only fill in the add screen; nothing downloads until you confirm. The app uses Node.js 18, the newest version made for Android. Node.js itself no longer gets security fixes for that version.
- **iPhone app.** The same rules as the Android app. iOS doesn't allow the WebAssembly that the usual `fetch` in Node.js needs, so this app makes its web requests another way, with the same address checks. When iOS has closed the engine's connections in the background, it starts again with a new key. The only iPhone permission it can ask for is your local network, when a peer is on your Wi-Fi; it works without it.
- **Dependencies.** `npm audit` flags the `ip` package, but only the tracker *server* code uses it, and this app never runs that code.

**Please don't** port-forward this app to the internet. To use it away from home, use a private network such as Tailscale (`*.ts.net` names are already allowed).
Torrenting shares your IP address with other peers; that's how the protocol works.
Only download things you have the right to download.

## Build the Android app

You need Node.js 20 or newer, a JDK, and the Android SDK with NDK 27.2.12479018. Run `npm install` in this folder, then in `android/`:

```bash
./gradlew assembleRelease
```

The app is written to `android/app/build/outputs/apk/release/app-release.apk`. The first build downloads [Node.js for Android](https://github.com/nodejs-mobile/nodejs-mobile) and checks it against a fixed checksum.

Without your own signing key the app is signed with that computer's debug key. That's fine for your own phone, but Android only accepts updates signed with the same key. `android/app/build.gradle` explains how to use your own.

## Build the iPhone app

You need a Mac with Xcode 16 or newer, and Node.js 20 or newer. Run `npm install` in this folder, then:

```bash
ios/package.sh ElectroMagnet.ipa
```

`ios/prepare.sh` downloads [Node.js for iPhone](https://github.com/nodejs-mobile/nodejs-mobile) and [XcodeGen](https://github.com/yonaskolb/XcodeGen), checks them against fixed checksums, and creates the Xcode project. `ios/simulator/run.sh results` tests the app in a simulator. A push to the `ios` branch does all of this on GitHub, and publishes a release if it changes `ios/VERSION`.

## Licence

ElectroMagnet is open source under the [MIT licence](LICENSE).

It's built on [WebTorrent](https://github.com/webtorrent/webtorrent), [Node.js for Android and iPhone](https://github.com/nodejs-mobile/nodejs-mobile) and other open-source software. Their licences are in the apps under **Settings → Licences**.
